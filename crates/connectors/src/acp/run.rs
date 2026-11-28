//! A call's process: the agent started in the conversation's first folder (a chat: a steady
//! empty one), its lines read until the call ends, all of it bounded as the other CLIs' calls
//! are (silence, exit, error output), and a stop that ends it at once.

use std::process::Stdio;

use alpaa_core::{Ask, Decision, End, Event, Stop};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::AcpConfig;
use super::antigravity::{self, Role};
use super::call::{Call, Outcome, Tag};
use super::kept;
use crate::agent::send::fail;
use crate::agent::wire::Halt;
use crate::classify::{self, Class};
use crate::cli::process::{DRAIN, Errors, IDLE, ended_with, fatal, finish, writer};
use crate::cli::{prepare_work_owned, steady};
use crate::platform;

/// What the call waited on gave.
enum Got {
    Line(std::io::Result<Option<String>>),
    Stop,
    Exited,
    Answer(Tag, Decision),
    Say(alpaa_core::Input),
    Late,
}

fn lost() -> End {
    End::failed(Stop::Lost, "Stopped.")
}

fn log_cut(
    events: &UnboundedSender<Event>,
    seen: &[(alpaa_core::Kind, String)],
    why: &str,
    halt: Halt,
) {
    for (kind, text) in fail(why, seen, halt).entries {
        let _ = events.send(Event::Entry { kind, text });
    }
}

/// Which of a1pa's agents a Google account's call runs; None: the conversation keeps agy's own
/// session (Smart-Compact off), on agy's own agent.
fn role(ask: &Ask) -> Option<Role> {
    let Some(tools) = &ask.tools else {
        return Some(Role::Bare);
    };
    if tools.native().is_some() {
        return None;
    }
    Some(match tools.mcp_url() {
        Some(_) => Role::Turn,
        None => Role::Solo,
    })
}

/// The sessions a Google account's call holds, forgotten if the call is dropped before its end
/// (the engine lets go of a compaction's attempt so): `settle` takes over from it.
struct Held {
    dir: Option<std::path::PathBuf>,
    ids: [Option<String>; 2],
}

impl Drop for Held {
    fn drop(&mut self) {
        let Some(dir) = self.dir.take() else {
            return;
        };
        let ids = std::mem::take(&mut self.ids);
        if ids.iter().all(Option::is_none) {
            return;
        }
        // Never blocks: the files go on a task of their own, on the runtime the call ran on.
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                for id in ids.into_iter().flatten() {
                    antigravity::forget(&dir, &id).await;
                }
            });
        }
    }
}

/// Once a Google account's call ended: its conversation's session kept for the next turn
/// when the call answered or was stopped (`kept`); every other session of a1pa's agents
/// forgotten, a1pa's journal keeping the conversation (one agy keeps for Smart-Compact off
/// stays agy's). Waited on unless `stop` comes: a Stop answers at once and the files go on their
/// own while agy lets them go.
async fn settle(
    agent: &AcpConfig,
    role: Option<Role>,
    ask: &Ask,
    call: &mut Call<'_>,
    thread: Option<&alpaa_core::Thread>,
    kept_ok: bool,
    stop: &CancellationToken,
) {
    let (Some(agy), Some(role)) = (&agent.antigravity, role) else {
        return;
    };
    let keeping = call.keeping.take();
    let session = call.session();
    // Owned: the sessions to forget outlive the call (two at most: the call's own, and a kept
    // one that did not go on).
    let mut gone: [Option<String>; 2] = [None, None];
    match (thread, keeping) {
        (Some(thread), Some(keeping)) => {
            gone[0] = match &keeping.stale {
                Some(stale) => Some(stale.clone()),
                None if !keeping.resumed => keeping.resume.clone(),
                None => None,
            };
            gone[1] = match session {
                Some(id) if kept_ok => {
                    kept::keep(&agy.dir, thread, ask, role, id.to_string(), &keeping)
                }
                other => other.map(str::to_string),
            };
        }
        _ => gone[1] = session.map(str::to_string),
    }
    if gone.iter().all(Option::is_none) {
        return;
    }
    // Owned: the task may outlive the call.
    let dir = agy.dir.clone();
    let forgotten = tokio::spawn(async move {
        for id in gone.into_iter().flatten() {
            antigravity::forget(&dir, &id).await;
        }
    });
    tokio::select! {
        _ = forgotten => {}
        () = stop.cancelled() => {}
    }
}

pub(super) async fn turn(
    agent: &AcpConfig,
    ask: &Ask,
    events: &UnboundedSender<Event>,
    inbox: &mut UnboundedReceiver<alpaa_core::Input>,
    stop: &CancellationToken,
) -> End {
    // Not installed, or not where its settings say: only the user can act.
    let Some(bin) = agent.program() else {
        // Owned: the end names the program, which each front end says in its own language.
        return End::failed(Stop::Missing, agent.command.clone());
    };
    let work = match ask.tools.as_ref().and_then(|t| t.work()) {
        Some(w) => match prepare_work_owned(w, "acp", stop).await {
            Ok(w) => Some(w),
            Err(end) => return end,
        },
        None => None,
    };
    // A chat works in a folder of its own that never changes: the agent may name its folder in
    // what it puts before our text, and a folder per call would change every prefix.
    let cwd = match &work {
        Some(w) => w.cwd().to_path_buf(),
        None => match steady("acp").await {
            Ok(dir) => dir,
            Err(e) => return End::failed(Stop::Down, format!("Could not prepare the agent: {e}")),
        },
    };
    let mut cmd = match crate::bench::command(&bin, ask) {
        Ok(command) => command,
        Err(error) => {
            return End::failed(
                Stop::Down,
                format!("Could not prepare the application bench: {error}"),
            );
        }
    };
    // A Google account: agy in its own Gemini folder, running a1pa's agent for the call, with
    // file-based token storage set before the user's variables so explicit user overrides still win.
    let role = agent.antigravity.as_ref().and_then(|_| role(ask));
    if let Some(agy) = &agent.antigravity {
        if let Err(e) = antigravity::prepare(agy).await {
            // Allocated: the words of a failure, once.
            return End::failed(Stop::Down, format!("Could not prepare Antigravity: {e}"));
        }
        cmd.args(antigravity::args(&agy.dir, role))
            .env(antigravity::FILE_TOKEN_STORAGE_ENV, "1");
    }
    cmd.args(&agent.args)
        .envs(agent.env.iter().map(|(k, v)| (k, v)))
        // Git takes long paths in a working copy deep in the data folder.
        .envs(platform::deep_env(&cwd))
        // a1pa's command line typed in its shell knows whose child it starts.
        .envs(platform::a1pa_env(work.as_ref()))
        .current_dir(&cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let why = format!("Could not start {}: {e}", agent.name);
            return End::failed(classify::rejected(ask), why);
        }
    };
    let conversation = work
        .as_ref()
        .and_then(|w| w.conversation_env())
        .map(|(_, id)| id);
    platform::guard_for(&child, conversation);
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        platform::kill(&mut child).await;
        return End::failed(Stop::Down, "The agent started without its pipes.");
    };
    let errors = Errors::read(stderr);
    let (input, mut writing) = writer(stdin);
    let mut call = Call::new(ask, cwd, work, input, events);
    call.antigravity = agent.antigravity.is_some();
    // A Google account's turn: its conversation's session goes on, or a new one opens and the
    // one that can no longer go on is forgotten (`kept`).
    let thread = ask
        .tools
        .as_ref()
        .and_then(|t| t.thread())
        .filter(|_| matches!(role, Some(Role::Turn | Role::Solo)));
    if let (Some(agy), Some(thread), Some(role)) = (&agent.antigravity, &thread, role) {
        call.keeping = Some(kept::take(&agy.dir, thread, ask, role));
    }
    // Owned: the folder and the ids, for a drop that outlives the call's borrows.
    let mut held = Held {
        dir: agent
            .antigravity
            .as_ref()
            .filter(|_| role.is_some())
            .map(|a| a.dir.clone()),
        ids: [
            call.keeping
                .as_ref()
                .and_then(|k| k.stale.clone().or_else(|| k.resume.clone())),
            None,
        ],
    };
    call.start();
    let mut lines = BufReader::new(stdout).lines();
    let mut broken: Option<String> = None;
    // Lines off the protocol: counted, never kept (see below).
    let mut stray = 0u32;
    let mut exited: Option<Instant> = None;
    while call.outcome.is_none() {
        let until = exited.map_or_else(|| Instant::now() + IDLE, |at| at + DRAIN);
        // An agent waiting on the user is not stuck, however long they take.
        let timed = exited.is_some() || !call.asking.waiting();
        let busy = call.asking.busy();
        let got = tokio::select! {
            l = lines.next_line() => Got::Line(l),
            _ = stop.cancelled() => Got::Stop,
            _ = child.wait(), if exited.is_none() => Got::Exited,
            Some((_, tag, decision)) = call.asking.next(), if busy => Got::Answer(tag, decision),
            Some(say) = inbox.recv() => Got::Say(say),
            _ = tokio::time::sleep_until(until), if timed => Got::Late,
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
                call.hand(say);
                continue;
            }
            Got::Late => {
                if exited.is_none() {
                    let minutes = IDLE.as_secs() / 60;
                    broken = Some(format!("The agent was silent for {minutes} minutes."));
                }
                break;
            }
        };
        let line = match line {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(e) => {
                broken = Some(format!("Could not read the agent: {e}"));
                break;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            // Its own logs, when it writes some there: not the protocol. They may quote the
            // conversation, which never goes above `trace` (AGENTS.md §5): only their count does.
            stray += 1;
            tracing::trace!("acp: {}", classify::clip(&line, 200));
            continue;
        };
        call.on(&msg);
        if held.ids[1].is_none()
            && let Some(id) = call.session()
        {
            // Owned: once, when the session is named. Listed at once: a crash from now on
            // leaves it for the next process to remove (`ledger`).
            held.ids[1] = Some(id.to_string());
            if let Some(dir) = &held.dir {
                super::ledger::opened(dir, id);
            }
        }
        call.flush_pending(stop).await;
    }
    if stray > 0 {
        tracing::debug!("acp: {stray} lines off the protocol");
    }
    // Read once: what follows ends the call one way or the other.
    let mut stopped = stop.is_cancelled();
    // What is below the agent, read before it is told: on its input closed it exits, and what
    // it started is no longer below it (`platform::below_now`).
    // The snapshot must precede session/close too: it may end the agent before a Stop arrives.
    // Owned: the process list survives that exit; a later scan would lose detached descendants.
    let below = platform::below_now(&child).await;
    if !stopped {
        // Adopt before closing the session, which may itself release the agent's process.
        platform::adopt(&child).await;
    }
    if stopped {
        // The agent is told (its waiting permissions answered, the prompt cancelled), what was
        // said written within a moment, then its tree ends: nothing it started outlives a stop.
        call.cancel();
        call.close();
        call.hang_up();
        let _ = tokio::time::timeout(std::time::Duration::from_millis(200), &mut writing).await;
    } else {
        if let Some(id) = call.close() {
            tokio::select! {
                biased;
                _ = stop.cancelled() => {}
                _ = super::close::wait(&mut lines, id) => {}
            }
        }
        stopped = stop.is_cancelled();
        if stopped {
            call.cancel();
        }
        call.hang_up();
        // Finish the queued close before dropping the pipe, bounded as a Stop's cancel is.
        let _ = tokio::time::timeout(std::time::Duration::from_millis(200), &mut writing).await;
    }
    writing.abort();
    drop(lines);
    // A stop ends all the call started; a broken call, the agent and its tree.
    if stopped {
        platform::stop_with(&mut child, below).await;
    } else if broken.is_some() {
        platform::kill(&mut child).await;
    }
    if stopped {
        // Never waited on: a stop answers at once; what the reply had stays in a kept session,
        // as it stays in the thread.
        held.dir = None;
        settle(agent, role, ask, &mut call, thread.as_ref(), true, stop).await;
        log_cut(events, call.updates.seen(), "stopped", Halt::Lost);
        let mut end = lost();
        end.left = call.left();
        // Messages can arrive while close is awaiting its acknowledgement. No prompt took
        // those still in the inbox: move them into the existing returned-message buffer.
        inbox.close();
        while let Ok(say) = inbox.try_recv() {
            end.left.extend(say.returned());
        }
        return end;
    }
    // Its input closed, the agent ends its session and exits; what it started for the user (a
    // dev server) lives on, as with the other coding agents.
    let answered = matches!(call.outcome, Some(Outcome::Done(_))) && broken.is_none();
    let (code, errors) = finish(&mut child, errors, stop, answered).await;
    let kept_ok =
        matches!(call.outcome, Some(Outcome::Done(_) | Outcome::Lost)) && broken.is_none();
    held.dir = None;
    settle(agent, role, ask, &mut call, thread.as_ref(), kept_ok, stop).await;
    let mut end = match (call.outcome.take(), broken) {
        (Some(Outcome::Done(text)), None) => End::ok(text),
        (Some(Outcome::Lost), None) => lost(),
        (outcome, broken) => {
            let (class, told) = match outcome {
                Some(Outcome::Failed(class, why)) => (Some(class), why),
                _ => (None, String::new()),
            };
            let broken = broken.unwrap_or_default();
            // Its error output may quote the conversation: its size only, above `trace`.
            tracing::debug!("acp: no answer, {} bytes of error output", errors.len());
            tracing::trace!("acp: {errors}");
            let why = [broken.as_str(), told.as_str(), fatal(&errors)]
                .into_iter()
                .find(|t| !t.trim().is_empty())
                .map_or_else(|| ended_with(&agent.name, code), str::to_string);
            let said = format!("{broken}\n{told}\n{errors}");
            // An outage the call told, or nothing it could tell, yields to the words.
            let class = class
                .filter(|c| !matches!(c, Class::Down | Class::Unknown))
                .or_else(|| classify::words(&said))
                .or(class)
                .unwrap_or(Class::Unknown);
            // When a plan's limit lifts, as the agent's own words say it ("Your limit will reset
            // in 5 days, 6 hours."): a used-up window, as the accounts' CLIs tell it.
            let words = if told.trim().is_empty() { &said } else { &told };
            if class == Class::Limit
                && let Some(window) = crate::reset::window(words)
            {
                let _ = events.send(window);
            }
            log_cut(events, call.updates.seen(), &why, Halt::Down);
            End::failed(classify::stop(class, ask), why)
        }
    };
    end.left = call.left();
    inbox.close();
    while let Ok(say) = inbox.try_recv() {
        end.left.extend(say.returned());
    }
    end
}
