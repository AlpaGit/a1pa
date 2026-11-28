//! A call through Codex's app server (JSON-RPC on stdio, one
//! message a line, as the app server's protocol schema says): `initialize` (with its
//! experimental API), `initialized`, the conversation's thread, opened empty in the first folder
//! (a chat or a compaction: a steady empty folder; `session`: `thread/resume` of an opening of
//! our own, else a fresh ephemeral `thread/start`),
//! then `turn/start` with the mode's policies (`codex_args::policy`) and our blocks as its input.
//! Nothing of a call before is in the thread: the view is the only continuity (docs/MEMORY.md
//! §7).
//!
//! Its approval requests (`item/commandExecution/requestApproval`,
//! `item/fileChange/requestApproval`, `item/permissions/requestApproval`, an MCP server's
//! `mcpServer/elicitation/request`) go to the user through `ToolHost::approve` while the call
//! goes on reading, and `serverRequest/resolved` takes one back; any other request is refused at
//! once. Messages handed mid-call are steered into the turn (`turn/steer`); one it does not
//! take, or one handed as it ends, goes on in a next turn of the same thread, as Claude Code's
//! do. The plan's windows come with the call (`account/rateLimits/updated`), or are read on its
//! own connection once it ends: no other process starts for them.

mod agents;
mod call;
mod reply;
mod rpc;
mod session;
mod tidy;

use std::process::Stdio;
use std::time::Duration;

use alpaa_core::{Ask, Decision, End, Event, Stop, Work};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::account::{Lane, ThreadUse};
use super::codex::{Codex, log_cut, lost};
use super::codex_args;
use super::process::{DRAIN, Errors, IDLE, ended_with, fatal, finish, writer};
use super::{Scratch, ScratchFor, blocked, prepare_work, steady};
use crate::agent::wire::Halt;
use crate::classify::{self, Class};
use crate::platform;
use crate::reset;
use call::Call;
use reply::Tag;
use rpc::Sent;

/// How long the plan's windows are waited for once the turn ended.
const LIMITS: Duration = Duration::from_secs(3);

/// What the call waited on gave.
enum Got {
    Line(std::io::Result<Option<String>>),
    Stop,
    Exited,
    Answer(Tag, Decision),
    Say(alpaa_core::Input),
    /// Silent too long, or the windows' read over its time.
    Late,
    /// The skills' root not answered in time: the thread opens without waiting more.
    Roots,
}

pub(super) async fn turn(
    codex: &Codex,
    (ask, lane): (&Ask, Lane),
    work: Option<&Work>,
    events: &UnboundedSender<Event>,
    inbox: &mut UnboundedReceiver<alpaa_core::Input>,
    stop: &CancellationToken,
) -> End {
    // Not installed, or not where its settings say: only the user can act, so a turn says so
    // at once, naming the program (as an agent's does).
    let Some(bin) = codex.bin() else {
        return End::failed(Stop::Missing, codex.config.program("codex"));
    };
    let work = match work {
        Some(w) => match prepare_work(w, "codex", stop).await {
            Ok(w) => Some(w),
            Err(end) => return end,
        },
        None => None,
    };
    let work = work.as_deref();
    let mcp = ask.tools.as_ref().and_then(|t| t.mcp_url());
    if ask.tools.is_some() && mcp.is_none() {
        tracing::warn!("codex: the tools have no MCP server; the call runs without them");
    }
    let status = tokio::select! {
        s = codex.account.status(codex.check()) => s,
        _ = stop.cancelled() => return lost(),
    };
    if let Some(why) = blocked(&status, "ChatGPT") {
        return End::failed(Stop::Auth, why);
    }
    // Its config before it starts: the servers a chat turns off are read from it, and a
    // conversation's agent works with the user's setup.
    codex.share_setup().await;
    // Only this thread's writer is serialized, not the account: different conversations keep
    // running concurrently. Take the lease before an account slot or a process is reserved.
    let native = ask.tools.as_ref().and_then(|t| t.native());
    // Owned id: held across asynchronous admission; native fresh threads have no shared id.
    let thread = match &native {
        Some(native) => native.resume.clone(),
        None => session::key(ask).map(|key| session::thread_id(&ask.pick.connector, &key)),
    };
    let _writer = if let Some(thread) = thread {
        let lease = if native.is_some() {
            codex
                .account
                .write_thread(&thread, stop, ThreadUse::Native)
                .await
        } else if !ask.foreground {
            tokio::select! {
                biased;
                () = lane.promoted() => codex.account.write_thread(&thread, stop, ThreadUse::Urgent).await,
                lease = codex.account.write_thread(&thread, stop, ThreadUse::Fresh) => lease,
            }
        } else {
            codex
                .account
                .write_thread(&thread, stop, ThreadUse::Fresh)
                .await
        };
        match lease {
            Ok(writer) => writer,
            Err(()) => return lost(),
        }
    } else {
        None
    };
    let (_room, mut pass) = tokio::select! {
        entered = codex.account.enter(lane) => entered,
        _ = stop.cancelled() => return lost(),
    };
    let scratch = match Scratch::new(ScratchFor::Codex).await {
        Ok(s) => s,
        Err(e) => return End::failed(Stop::Down, format!("Could not prepare Codex: {e}")),
    };
    // Smart-Compact off: the conversation's own thread, with Codex's own prompt (docs/MEMORY.md
    // §9 bis); else ours, on a thread opened empty.
    let prompt = scratch.path().join("instructions.md");
    if native.is_none()
        && let Err(e) = tokio::fs::write(&prompt, ask.system.as_bytes()).await
    {
        return End::failed(Stop::Down, format!("Could not prepare Codex: {e}"));
    }
    // A chat works in a folder of its own that never changes: a folder per call would be the
    // thread's, and its prefix would differ from one call to the next.
    let cwd = match work {
        Some(w) => w.cwd().to_path_buf(),
        None => match steady("codex").await {
            Ok(dir) => dir,
            Err(e) => return End::failed(Stop::Down, format!("Could not prepare Codex: {e}")),
        },
    };
    let policy = work.map_or_else(codex_args::chat_policy, codex_args::policy);
    // A chat or a compaction has our tools only: the account's own MCP servers stay off. The
    // server of a1pa's conversations stays off in every call (`OUTSIDE`).
    let config = tokio::fs::read_to_string(codex.home().join("config.toml")).await;
    let mut all = codex_args::their_servers(&config.unwrap_or_default());
    // A project's own settings may name it too (Codex reads them in the folder it works in).
    let project = match work {
        Some(w) => tokio::fs::read_to_string(w.cwd().join(".codex").join("config.toml"))
            .await
            .ok(),
        None => None,
    };
    let named = |servers: &[String]| servers.iter().any(|name| name == crate::cli::OUTSIDE);
    let outside = named(&all)
        || project
            .as_ref()
            .is_some_and(|c| named(&codex_args::their_servers(c)));
    let python = ask.tools.as_ref().is_some_and(|t| t.python_only());
    if python && let Some(project) = &project {
        for server in codex_args::their_servers(project) {
            if !all.contains(&server) {
                all.push(server);
            }
        }
    }
    // Copied: the servers its sub-agents' tidying turns off too, past the call's own list.
    let servers = all.clone();
    let theirs = (work.is_none() || python).then_some(all);
    let mut harness = codex_args::app_args(
        native.is_none().then_some(prompt.as_path()),
        mcp.as_deref(),
        theirs.as_deref(),
        outside,
    );
    if python {
        // Keep project instructions from the working folder while using the chat's tool set.
        if let Some(at) = harness.iter().position(|s| s == "project_doc_max_bytes=0") {
            harness.drain(at - 1..=at);
        }
    }
    let mut cmd = match crate::bench::command(&bin, ask) {
        Ok(command) => command,
        Err(error) => {
            return End::failed(
                Stop::Down,
                format!("Could not prepare the application bench: {error}"),
            );
        }
    };
    cmd.args(&harness)
        // The user's own after ours (`app-server`'s options).
        .args(&codex.config.args)
        // Python's selected surface wins over the account's optional tool overrides.
        .args(if python { &harness[1..] } else { &[] })
        // Native and Python modes use the same tabs shown in a1pa, never a second browser.
        .args(codex_args::browser_args())
        // The user's family limit is enforced by a1pa's launch tool, across CLI processes. The
        // flags follow the account's arguments so a native tool cannot evade that limit.
        .args(codex_args::subagents_args(
            ask.tools.as_ref().is_none_or(|t| t.native_subagents()),
        ))
        .env_clear()
        .envs(codex.env())
        // Git takes long paths in a working copy deep in the data folder.
        .envs(crate::platform::deep_env(&cwd))
        // a1pa's command line typed in its shell knows whose child it starts.
        .envs(crate::platform::a1pa_env(work))
        .current_dir(&cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let why = format!("Could not start Codex: {e}");
            return End::failed(classify::rejected(ask), why);
        }
    };
    let conversation = work.and_then(|w| w.conversation_env()).map(|(_, id)| id);
    platform::guard_for(&child, conversation);
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        platform::kill(&mut child).await;
        return End::failed(Stop::Down, "Codex started without its pipes.");
    };
    let errors = Errors::read(stderr);
    let (input, writing) = writer(stdin);
    let windows = codex.account.windows.clone();
    let mut call = Call::new(ask, cwd, policy, input, events, windows, scratch.path());
    if _writer.is_none() {
        // No shared writer was acquired: go directly to an ephemeral thread, without probing
        // the busy session again. Native history calls never take this fallback.
        call.key = None;
    }
    // Shared cancellation: async input admission observes the same Stop as the read loop.
    call.stop = stop.clone();
    call.native = native;
    // Allocated: the path of the skills' folder, once per call.
    call.skills = work.and_then(Work::skills).map(|s| s.join("skills"));
    let init = json!({
        "clientInfo": {"name": "a1pa", "title": "a1pa", "version": env!("CARGO_PKG_VERSION")},
        "capabilities": {"experimentalApi": true},
    });
    call.rpc.request("initialize", init, Sent::Init);
    let mut lines = BufReader::new(stdout).lines();
    let mut broken: Option<String> = None;
    let mut told_gate = false;
    // Lines off the protocol: counted, never kept (see below).
    let mut stray = 0u32;
    // When Codex exited: its output then has `DRAIN` to end (a child of it may hold it).
    let mut exited: Option<Instant> = None;
    while !call.done {
        let until = call
            .reading
            .unwrap_or_else(|| exited.map_or_else(|| Instant::now() + IDLE, |at| at + DRAIN));
        // A CLI waiting on the user is not stuck, however long they take.
        let timed = call.reading.is_some() || exited.is_some() || !call.asking.waiting();
        let steering = call.turn.is_some() && call.outcome.is_none();
        let busy = call.asking.busy();
        let roots_at = call.roots.as_ref().map(|r| r.0);
        let got = tokio::select! {
            l = lines.next_line() => Got::Line(l),
            _ = stop.cancelled() => Got::Stop,
            _ = child.wait(), if exited.is_none() => Got::Exited,
            Some((_, tag, decision)) = call.asking.next(), if busy => Got::Answer(tag, decision),
            Some(say) = inbox.recv(), if steering => Got::Say(say),
            _ = tokio::time::sleep_until(until), if timed => Got::Late,
            _ = tokio::time::sleep_until(roots_at.unwrap_or(until)), if roots_at.is_some() => Got::Roots,
        };
        let line = match got {
            Got::Line(line) => line,
            Got::Stop => break,
            Got::Exited => {
                exited = Some(Instant::now());
                continue;
            }
            Got::Answer(tag, decision) => {
                call.answer(tag, decision);
                continue;
            }
            Got::Say(say) => {
                call.steer(vec![say]).await;
                continue;
            }
            Got::Roots => {
                tracing::debug!("codex did not answer for the skills' root: the thread opens");
                call.roots_done().await;
                continue;
            }
            Got::Late => {
                if call.reading.is_none() && exited.is_none() {
                    broken = Some(format!(
                        "Codex was silent for {} minutes.",
                        IDLE.as_secs() / 60
                    ));
                }
                break;
            }
        };
        let line = match line {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(e) => {
                broken = Some(format!("Could not read Codex: {e}"));
                break;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            // Its own logs, when a version writes some there: not the protocol. They may quote
            // the conversation, which never goes above `trace` (AGENTS.md §5): only their count
            // does.
            stray += 1;
            tracing::trace!("codex: {}", classify::clip(&line, 200));
            continue;
        };
        call.on(&msg, inbox).await;
        if call.stream.began && !told_gate {
            told_gate = true;
            pass.begun();
        }
    }
    if stray > 0 {
        tracing::debug!("codex: {stray} lines off the protocol");
    }
    // However the call ended (a Stop, a silence, its output closed), a sub-agent still at work
    // goes with its process; their threads leave nothing in Codex's lists once it exited
    // (`tidy`: a rollout it still holds would not move).
    call.agents_end();
    // With Smart-Compact off the thread is Codex's own, its history kept: a later turn may
    // still speak to a sub-agent of this one, whose thread then stays.
    let threads = match call.native {
        Some(_) => Vec::new(),
        None => call.agents_threads(),
    };
    let tidy = move || tidy::spawn(bin, codex.env(), servers, threads);
    // Read once: what follows ends the call one way or the other. A stop ends all the call
    // started, before its input closes (it would exit, and what it started would no longer be
    // below it); another end leaves what it started for the user (a dev server in a session of
    // its own) to die with the app (`platform::adopt`), and a broken call takes the CLI and its
    // tree.
    let stopped = stop.is_cancelled();
    if stopped {
        platform::stop(&mut child).await;
    } else {
        platform::adopt(&child).await;
    }
    writing.abort();
    drop(lines);
    if !stopped && broken.is_some() {
        platform::kill(&mut child).await;
    }
    if stopped {
        tidy();
        log_cut(events, call.stream.seen(), "stopped", Halt::Lost);
        let mut end = lost();
        end.left = call.left();
        return end;
    }
    let answered = call.outcome.as_ref().is_some_and(|o| o.ok) && broken.is_none();
    let (code, errors) = finish(&mut child, errors, stop, answered).await;
    tidy();
    let mut end = match (&call.outcome, &broken) {
        // The turn completed: however Codex exits after, the answer stands.
        (Some(out), None) if out.ok => End::ok(out.text.clone()),
        _ => {
            let failed = call.outcome.as_ref().filter(|o| !o.ok);
            let told = failed.map_or("", |o| o.text.as_str());
            let event = call.stream.error.as_deref().unwrap_or_default();
            let broken = broken.as_deref().unwrap_or_default();
            // Its error output may quote the conversation: its size only, above `trace`.
            tracing::debug!("codex: no answer, {} bytes of error output", errors.len());
            tracing::trace!("codex: {errors}");
            let why = [broken, told, event, fatal(&errors)]
                .into_iter()
                .find(|t| !t.trim().is_empty())
                .map_or_else(
                    || {
                        format!(
                            "{} Run codex to check its login and plan limits.",
                            ended_with("Codex", code)
                        )
                    },
                    str::to_string,
                );
            let said = format!("{broken}\n{told}\n{event}\n{errors}");
            // The words decide, as on every path (Codex tags a workspace out of credits as a
            // usage limit); its tag only sorts what they leave unsaid.
            let class = classify::words(&said)
                .or_else(|| failed.and_then(|o| class_of(&o.info)))
                .unwrap_or(Class::Unknown);
            // When the limit lifts, as Codex says it, if no window said it.
            if class == Class::Limit
                && !call.told
                && let Some(window) = reset::window(&said)
            {
                let _ = events.send(window);
            }
            log_cut(events, call.stream.seen(), &why, Halt::Down);
            End::failed(classify::stop(class, ask), why)
        }
    };
    match end.stop {
        Some(Stop::Auth) => {
            pass.signed_out();
            codex.account.forget_status().await;
        }
        // A usage limit is the account's own answer: its session works.
        Some(Stop::Limit) => pass.begun(),
        _ => {}
    }
    end.left = call.left();
    end
}

/// What Codex's own tag on a failure says, when it says it plainly and its words do not.
fn class_of(info: &Value) -> Option<Class> {
    let word = info
        .as_str()
        .map(str::to_string)
        .or_else(|| info.as_object()?.keys().next().cloned())?
        .to_ascii_lowercase();
    if word.contains("usagelimit") {
        Some(Class::Limit)
    } else if word.contains("unauthorized") {
        Some(Class::Auth)
    } else if word.contains("overloaded") {
        Some(Class::Busy)
    } else if word.contains("contextwindow") || word.contains("badrequest") {
        Some(Class::Reject)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codexs_own_word_on_a_failure() {
        assert_eq!(class_of(&json!("usageLimitExceeded")), Some(Class::Limit));
        assert_eq!(class_of(&json!("unauthorized")), Some(Class::Auth));
        assert_eq!(class_of(&json!("serverOverloaded")), Some(Class::Busy));
        assert_eq!(
            class_of(&json!("contextWindowExceeded")),
            Some(Class::Reject)
        );
        assert_eq!(
            class_of(&json!({"httpConnectionFailed": {"httpStatusCode": 502}})),
            None
        );
        assert_eq!(class_of(&Value::Null), None);
    }
}
